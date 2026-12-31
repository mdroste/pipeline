const pdfProps = vi.hoisted(() => ({
  current: null as null | {
    initialPage?: number;
    position?: { page: number };
    onPosition?: (value: { page: number }) => void;
  },
}));
vi.mock("./file-workspace/PdfReader", () => ({
  default: (props: {
    fallback: import("react").ReactNode;
    position?: { page: number };
  }) => {
    pdfProps.current = props;
    return <>{props.fallback}</>;
  },
}));
const attach = vi.hoisted(() => vi.fn());
vi.mock("./WorkspaceContextTray", () => ({ addContextObject: attach }));
const paperSearch = vi.hoisted(() => vi.fn());
vi.mock("../lib/workbench/researchClient", () => ({
  researchClient: { paperSearch },
}));
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ReactMarkdown from "react-markdown";
import { fileMarkdownComponents } from "./file-workspace/markdownComponents";
import WorkspaceDocumentReader from "./WorkspaceDocumentReader";
import type { DocumentSelection, DocumentView } from "../lib/projectClient";
const read = vi.hoisted(() => vi.fn());
vi.mock("../lib/projectClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/projectClient")>()),
  projectClient: { read },
}));
vi.mock("./ReportViewer", () => ({
  default: ({ markdown }: { markdown: string }) => (
    <ReactMarkdown components={fileMarkdownComponents}>
      {markdown}
    </ReactMarkdown>
  ),
}));
const capture = vi.hoisted(() => ({ read: vi.fn(), release: vi.fn() }));
vi.mock("../lib/fileWorkspaceClient", () => ({
  workspaceFileAdapter: () => capture,
}));
vi.mock("./file-workspace/FileWorkspace", () => ({
  default: ({ initial }: { initial: { path: string } }) => (
    <div>{initial.path}</div>
  ),
}));
const view = (text: string): DocumentView => ({
  title: "Paper",
  revision: {
    id: "revision",
    paperId: "paper",
    inputKind: "text",
    contentHash: "abcdef",
    entrypoint: "paper.txt",
    textReference: null,
    dependencyManifest: {},
    compiledArtifactId: null,
    extraction: { status: "complete" },
    captureComplete: true,
    capturedAt: "now",
  },
  start: 0,
  end: text.length,
  totalBytes: text.length,
  pageCount: null,
  page: null,
  imageUrl: null,
  text,
});
beforeEach(() => {
  localStorage.clear();
  read.mockReset();
  capture.read.mockReset();
  capture.release.mockReset();
  paperSearch.mockReset();
  attach.mockReset();
});
afterEach(cleanup);
/** Resolves once the document's text is on the page. */
const textShown = () =>
  waitFor(() => expect(document.querySelector("pre")).toHaveTextContent(/./));
const chooseForSelection = (name: string) => {
  fireEvent.click(
    screen.getByRole("button", { name: "More for this selection" }),
  );
  fireEvent.click(screen.getByRole("menuitem", { name }));
};
/** The find row. Its own button is "Find" too, like the one that opens it. */
const findBar = () => within(screen.getByRole("search"));
const findField = () =>
  findBar().getByRole("textbox", { name: "Find in document" });
const submitFind = () =>
  fireEvent.click(findBar().getByRole("button", { name: "Find" }));
it("reading source and math needs no conversation action", async () => {
  read.mockResolvedValue(view("Exact original passage"));
  const action = vi.fn();
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={action}
      onError={vi.fn()}
    />,
  );
  await screen.findByText("Exact original passage");
  fireEvent.click(screen.getByRole("radio", { name: "Preview" }));
  const passage = await screen.findByText("Exact original passage");
  const hint = "Use Source to attach an exact selection.";
  expect(screen.queryByText(hint)).toBeNull();
  // The way to an exact selection matters once some preview text is selected.
  window.getSelection()!.selectAllChildren(passage);
  fireEvent(document, new Event("selectionchange"));
  expect(await screen.findByText(hint)).toBeVisible();
  window.getSelection()!.removeAllRanges();
  fireEvent(document, new Event("selectionchange"));
  await waitFor(() => expect(screen.queryByText(hint)).toBeNull());
  expect(action).not.toHaveBeenCalled();
});
it("releases captured PDFs probed as images and links, even after closing the reader", async () => {
  read.mockResolvedValue(view("![Plot](plot.pdf) [Appendix](appendix.pdf)"));
  capture.read.mockResolvedValueOnce({
    mime: "application/pdf",
    streamToken: "image",
  });
  const { unmount } = render(reader(position));
  await textShown();
  fireEvent.click(screen.getByRole("radio", { name: "Preview" }));
  await screen.findByText(/Image unavailable: plot.pdf/);
  expect(capture.release).toHaveBeenCalledWith("image");

  const link = screen.getByRole("link", { name: "Appendix" });
  capture.read.mockResolvedValueOnce({ streamToken: "link" });
  fireEvent.click(link);
  await screen.findByText("appendix.pdf");
  expect(capture.release).toHaveBeenCalledWith("link");
  fireEvent.click(screen.getByRole("button", { name: "Return to document" }));

  let finish!: () => void;
  capture.read.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = () => resolve({ streamToken: "late" });
      }),
  );
  fireEvent.click(link);
  unmount();
  finish();
  await waitFor(() => expect(capture.release).toHaveBeenCalledWith("late"));
  expect(capture.release).toHaveBeenCalledTimes(3);
});
it("attaches the immutable selection when opening an annotation", async () => {
  read.mockResolvedValue(view("Original passage"));
  const action = vi.fn();
  const selection = {
    revisionId: "revision",
    revisionHash: "abcdef",
    start: 0,
    end: 8,
    quote: "Original",
    page: null,
    region: null,
  };
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      initialSelection={selection}
      tools={null}
      onSelection={action}
      onError={vi.fn()}
    />,
  );
  await screen.findByText("Original passage");
  chooseForSelection("Add action item");
  expect(action).toHaveBeenCalledWith(selection, "task");
});
it("opens an annotation at its passage instead of the saved scroll position", async () => {
  localStorage.setItem(
    "pipeline.reader.workspace.revision",
    JSON.stringify({ start: 0, mode: "source", scroll: 120 }),
  );
  read.mockResolvedValue(view("Original passage"));
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      initialSelection={{
        revisionId: "revision",
        revisionHash: "abcdef",
        start: 0,
        end: 8,
        quote: "Original",
        page: null,
        region: null,
      }}
      tools={null}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  const scroller = (await screen.findByText("Original passage")).closest(
    ".overflow-auto",
  )!;
  await act(
    () => new Promise((resolve) => requestAnimationFrame(() => resolve(null))),
  );
  // The saved offset (120) belonged to an earlier reading of this segment.
  expect(scroller.scrollTop).toBe(0);
  expect(layout()).toMatchObject({ start: 0, scroll: 0 });
});
it("ignores a stale reader request after switching to a PDF page", async () => {
  let resolveOld!: (value: DocumentView) => void;
  read.mockResolvedValueOnce({
    ...view("first"),
    revision: { ...view("").revision, inputKind: "pdf" },
  });
  const error = vi.fn();
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={error}
    />,
  );
  await screen.findByText("first");
  read.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        resolveOld = resolve;
      }),
  );
  fireEvent.click(screen.getByRole("radio", { name: "PDF" }));
  fireEvent.click(
    await screen.findByRole("button", { name: "Open rendered page images" }),
  );
  read.mockResolvedValueOnce({
    ...view("latest"),
    revision: { ...view("").revision, inputKind: "pdf" },
    page: 2,
    imageUrl: "data:image/jpeg;base64,AA==",
  });
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  await screen.findByAltText("Paper, page 2");
  resolveOld({ ...view("stale"), title: "Stale paper" });
  await waitFor(() => expect(screen.queryByText("Stale paper")).toBeNull());
  expect(error).not.toHaveBeenCalled();
});

it("reads Markdown with highlighting without crashing its parent", async () => {
  const markdown = view("# Research note\nA stable **claim** and $α=2$.");
  markdown.revision.entrypoint = "note.md";
  read.mockResolvedValue(markdown);
  const error = vi.fn();
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={error}
    />,
  );
  await textShown();
  await waitFor(() =>
    expect(document.querySelector("pre")?.textContent).toContain(
      "Research note",
    ),
  );
  expect(error).not.toHaveBeenCalled();
});

const pdfView = (page: number | null = null): DocumentView => ({
  ...view("PDF text"),
  revision: { ...view("").revision, inputKind: "pdf" },
  pageCount: 4,
  page,
  imageUrl: page ? "data:image/jpeg;base64,AA==" : null,
});
const layout = () =>
  JSON.parse(localStorage.getItem("pipeline.reader.workspace.revision")!);

it("follows the interactive PDF’s own page and leaves page controls to it", async () => {
  read.mockResolvedValue(pdfView());
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  await screen.findByText("PDF text");
  fireEvent.click(screen.getByRole("radio", { name: "PDF" }));
  await screen.findByRole("button", { name: "Open rendered page images" });
  expect(screen.queryByLabelText("PDF page")).toBeNull();
  expect(pdfProps.current?.initialPage).toBeUndefined();
  expect(pdfProps.current?.position).toEqual({ page: 1 });
  act(() => pdfProps.current?.onPosition?.({ page: 3 }));
  expect(pdfProps.current?.position).toEqual({ page: 3 });
  expect(layout()).toMatchObject({ page: 3, mode: "page" });
});

it("sanitizes saved and typed page numbers instead of crashing", async () => {
  localStorage.setItem(
    "pipeline.reader.workspace.revision",
    JSON.stringify({ page: 2.5, mode: "page" }),
  );
  read.mockImplementation(async (_w, _r, _s, page: number | null) =>
    pdfView(page),
  );
  const error = vi.fn();
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={error}
    />,
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "Open rendered page images" }),
  );
  expect(pdfProps.current?.position).toEqual({ page: 2 });
  const box = await screen.findByLabelText("PDF page");
  expect(box).toHaveValue(2);
  fireEvent.change(box, { target: { value: "3.7" } });
  expect(read).not.toHaveBeenLastCalledWith("workspace", "revision", 0, 3);
  fireEvent.keyDown(box, { key: "Enter" });
  await screen.findByAltText("Paper, page 3");
  fireEvent.change(box, { target: { value: "9" } });
  fireEvent.blur(box);
  await screen.findByAltText("Paper, page 4");
  expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
  expect(paperSearch).not.toHaveBeenCalled();
  expect(error).not.toHaveBeenCalled();
});

it("restores the saved scroll only for its own segment and opens a new segment at the top", async () => {
  localStorage.setItem(
    "pipeline.reader.workspace.revision",
    JSON.stringify({ start: 0, mode: "source", scroll: 120 }),
  );
  read
    .mockResolvedValueOnce({
      ...view("First segment"),
      end: 13,
      totalBytes: 30,
    })
    .mockResolvedValueOnce({
      ...view("Second segment"),
      start: 13,
      end: 27,
      totalBytes: 30,
    });
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  const scroller = (await screen.findByText("First segment")).closest(
    ".overflow-auto",
  )!;
  await waitFor(() => expect(scroller.scrollTop).toBe(120));
  scroller.scrollTop = 900;
  fireEvent.scroll(scroller);
  await waitFor(() => expect(layout().scroll).toBe(900));
  fireEvent.click(screen.getByRole("button", { name: "Next text segment" }));
  await screen.findByText("Second segment");
  await waitFor(() => expect(scroller.scrollTop).toBe(0));
  expect(layout()).toMatchObject({ start: 13, scroll: 0 });
});

const reader = (initialSelection: DocumentSelection) => (
  <WorkspaceDocumentReader
    workspaceId="workspace"
    revisionId="revision"
    initialSelection={initialSelection}
    tools={null}
    onSelection={vi.fn()}
    onError={vi.fn()}
  />
);
const position: DocumentSelection = {
  revisionId: "revision",
  revisionHash: "abcdef",
  start: 40,
  end: null,
  quote: "",
  page: null,
  region: null,
};
it("treats an opened position as a place to read, not a selection", async () => {
  read.mockResolvedValue(view("Opened passage"));
  render(reader(position));
  await screen.findByText("Opened passage");
  expect(read).toHaveBeenCalledWith("workspace", "revision", 40, null);
  expect(screen.queryByText("Page null region")).toBeNull();
  expect(screen.queryByRole("button", { name: "Ask" })).toBeNull();
  expect(
    screen.queryByRole("button", { name: "More for this selection" }),
  ).toBeNull();
});
it("starts from the saved position when the selection is another document’s", async () => {
  localStorage.setItem(
    "pipeline.reader.workspace.revision",
    JSON.stringify({ start: 90 }),
  );
  read.mockResolvedValue(view("Saved place"));
  render(
    reader({
      ...position,
      revisionId: "another",
      start: 7,
      end: 12,
      quote: "Old passage",
    }),
  );
  await screen.findByText("Saved place");
  expect(read).toHaveBeenCalledWith("workspace", "revision", 90, null);
  expect(screen.queryByText("Old passage")).toBeNull();
  expect(screen.queryByRole("button", { name: "Ask" })).toBeNull();
});
it("shows an opened passage in the text, whichever view was last used", async () => {
  localStorage.setItem(
    "pipeline.reader.workspace.revision",
    JSON.stringify({ mode: "rendered" }),
  );
  read.mockResolvedValue(view("Opened passage"));
  render(reader(position));
  await screen.findByText("Opened passage");
  expect(screen.getByRole("radio", { name: "Source" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
});

it("stops saying it is opening after a failed read, and can retry", async () => {
  const onError = vi.fn();
  read.mockRejectedValueOnce({ message: "Revision is unavailable" });
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={onError}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t open this document.",
  );
  expect(onError).toHaveBeenCalledWith("Revision is unavailable");

  read.mockResolvedValue(view("Recovered passage"));
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByText("Recovered passage");
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

it("saves the passage on screen from a highlighted file with Windows line endings", async () => {
  const lines = Array.from(
    { length: 40 },
    (_, line) => `\\section{Line ${line}} café text ${line}`,
  );
  const text = lines.join("\r\n");
  const opened = view(text);
  read.mockResolvedValue({
    ...opened,
    revision: { ...opened.revision, entrypoint: "paper.tex" },
  });
  const onSelection = vi.fn();
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={onSelection}
      onError={vi.fn()}
    />,
  );
  await textShown();
  const code = await waitFor(() => {
    const element = document.querySelector("pre code");
    expect(element).not.toBeNull();
    return element!;
  });
  // The parser has already dropped the carriage returns from this text.
  expect(code.textContent).not.toContain("\r");

  const wanted = "text 30";
  const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
  let node: Node | null;
  while ((node = walker.nextNode()) && !node.textContent!.includes(wanted));
  const at = node!.textContent!.indexOf(wanted);
  const range = document.createRange();
  range.setStart(node!, at);
  range.setEnd(node!, at + wanted.length);
  const selected = window.getSelection()!;
  selected.removeAllRanges();
  selected.addRange(range);
  fireEvent.mouseUp(code.parentElement!);

  await screen.findByRole("button", { name: "Ask" });
  chooseForSelection("Add note");
  const selection = onSelection.mock.calls[0][0] as DocumentSelection;
  expect(selection.quote).toBe(wanted);
  const before = text.slice(0, text.indexOf(`café ${wanted}`) + 5);
  const start = new TextEncoder().encode(before).length;
  expect(selection.start).toBe(start);
  expect(selection.end).toBe(start + wanted.length);
  chooseForSelection("Add to conversation");
  expect(attach).toHaveBeenCalledWith("workspace", {
    kind: "paper",
    id: "revision",
    revision: "abcdef",
    start,
    end: start + wanted.length,
  });
});

it("says when a search finds nothing and when its list is cut", async () => {
  read.mockResolvedValue(view("Some text"));
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  await textShown();
  expect(screen.queryByRole("search")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Find" }));
  const box = findField();
  expect(screen.queryByText("No matches.")).toBeNull();
  paperSearch.mockResolvedValueOnce([]);
  fireEvent.change(box, { target: { value: "absent" } });
  submitFind();
  expect(await screen.findByText("No matches.")).toBeVisible();
  paperSearch.mockResolvedValueOnce(
    Array.from({ length: 20 }, (_, start) => ({
      start,
      excerpt: `Match ${start}`,
    })),
  );
  fireEvent.change(box, { target: { value: "text" } });
  expect(screen.queryByText("No matches.")).toBeNull();
  submitFind();
  expect(await screen.findByText("1 of 20+")).toBeVisible();
});

it("finds a literal in just this segment and opens its byte offset in the source", async () => {
  read.mockResolvedValue({
    ...view("café π [x]"),
    start: 80,
    end: 92,
    totalBytes: 215,
  });
  const tools = document.createElement("div");
  document.body.append(tools);
  try {
    render(
      <WorkspaceDocumentReader
        tools={tools}
        workspaceId="workspace"
        revisionId="revision"
        onSelection={vi.fn()}
        onError={vi.fn()}
      />,
    );
    await screen.findByText("Continues");
    expect(screen.queryByText("Paper")).toBeNull();
    const find = screen.getByRole("button", { name: "Find" });
    expect(tools).toContainElement(find);
    fireEvent.click(screen.getByRole("radio", { name: "Preview" }));
    fireEvent.click(find);
    fireEvent.click(screen.getByRole("combobox", { name: "Search scope" }));
    fireEvent.click(screen.getByRole("option", { name: "This segment" }));
    fireEvent.change(findField(), {
      target: { value: "[x]" },
    });
    submitFind();
    expect(screen.getByText("1 of 1")).toBeVisible();
    expect(screen.queryByRole("menu", { name: "Matches" })).toBeNull();
    expect(findField()).toHaveValue("[x]");
    expect(read).toHaveBeenLastCalledWith("workspace", "revision", 89, null);
    expect(paperSearch).not.toHaveBeenCalled();
    expect(screen.getByRole("radio", { name: "Source" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    fireEvent.click(screen.getByRole("button", { name: "Close find" }));
    expect(screen.queryByRole("search")).toBeNull();
  } finally {
    tools.remove();
  }
});
it("opens a whole-document hit beyond the current segment and returns focus after Escape", async () => {
  read.mockResolvedValue({ ...view("First segment"), totalBytes: 500 });
  paperSearch.mockResolvedValueOnce([
    { start: 267, excerpt: "Matching passage" },
  ]);
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  await screen.findByText("First segment");
  const find = screen.getByRole("button", { name: "Find" });
  fireEvent.click(find);
  fireEvent.keyDown(findField(), { key: "Escape" });
  expect(find).toHaveFocus();
  fireEvent.click(find);
  fireEvent.change(findField(), {
    target: { value: "passage" },
  });
  submitFind();
  const count = await screen.findByRole("button", {
    name: "Show matches, 1 of 1",
  });
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 267, null);
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(count);
  expect(
    screen.getByRole("menuitemradio", { name: "Matching passage" }),
  ).toBeVisible();
});

it("cycles through the matches without repeating a search or expanding the excerpts", async () => {
  read.mockImplementation(async (_workspace, _revision, start: number) => ({
    ...view("example"),
    start,
    end: start + 7,
    totalBytes: 500,
  }));
  paperSearch.mockResolvedValueOnce([
    { start: 45, excerpt: "first example" },
    { start: 118, excerpt: "next example" },
  ]);
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  await textShown();
  fireEvent.click(screen.getByRole("button", { name: "Find" }));
  const field = findField();
  fireEvent.change(field, { target: { value: "example" } });
  submitFind();
  await screen.findByRole("button", { name: "Show matches, 1 of 2" });
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 45, null);
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.keyDown(field, { key: "Enter" });
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 118, null);
  fireEvent.click(screen.getByRole("button", { name: "Next match" }));
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 45, null);
  fireEvent.keyDown(field, { key: "Enter", shiftKey: true });
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 118, null);
  fireEvent.click(screen.getByRole("button", { name: "Show matches, 2 of 2" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "first example" }));
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 45, null);
  expect(paperSearch).toHaveBeenCalledOnce();
  const passage = screen.getByText("example", { selector: "pre" });
  passage.focus();
  fireEvent.keyDown(passage, { key: "f", metaKey: true });
  expect(field).toHaveFocus();
  expect(field).toHaveProperty("selectionStart", 0);
  expect(field).toHaveProperty("selectionEnd", "example".length);
  fireEvent.change(field, { target: { value: "new search" } });
  expect(screen.getByRole("button", { name: "Next match" })).toBeDisabled();
  expect(findBar().getByRole("button", { name: "Find" })).toBeEnabled();
});

it("marks each occurrence on a repeated line and returns from a linked preview on a search hit", async () => {
  read.mockResolvedValue(view("[Appendix](appendix.pdf)"));
  capture.read.mockResolvedValueOnce({ streamToken: "link" });
  const excerpt = "labor supply and labor demand";
  paperSearch.mockResolvedValueOnce([
    { start: 100, line: 2, excerpt },
    { start: 117, line: 2, excerpt },
  ]);
  render(reader(position));
  await textShown();
  fireEvent.click(screen.getByRole("radio", { name: "Preview" }));
  fireEvent.click(await screen.findByRole("link", { name: "Appendix" }));
  await screen.findByText("appendix.pdf");
  fireEvent.click(screen.getByRole("button", { name: "Find" }));
  fireEvent.change(findField(), {
    target: { value: "labor" },
  });
  submitFind();
  fireEvent.click(
    await screen.findByRole("button", { name: "Show matches, 1 of 2" }),
  );
  expect(screen.queryByText("appendix.pdf")).toBeNull();
  const [first, second] = screen.getAllByRole("menuitemradio");
  expect(first.querySelector("mark")?.previousSibling).toBeNull();
  expect(second.querySelector("mark")?.previousSibling?.textContent).toBe(
    "labor supply and ",
  );
  fireEvent.click(second);
  expect(read).toHaveBeenLastCalledWith("workspace", "revision", 117, null);
});

it("offers a folder capture's files until one is open", async () => {
  const captured = view("Main text");
  read.mockResolvedValue({
    ...captured,
    revision: {
      ...captured.revision,
      inputKind: "source_tree",
      dependencyManifest: { files: [{ path: "main.tex" }, { path: "a.bib" }] },
    },
  });
  const onCapturedFiles = vi.fn();
  render(
    <WorkspaceDocumentReader
      workspaceId="workspace"
      revisionId="revision"
      tools={null}
      onCapturedFiles={onCapturedFiles}
      onSelection={vi.fn()}
      onError={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(onCapturedFiles).toHaveBeenLastCalledWith(
      expect.objectContaining({ paths: ["main.tex", "a.bib"] }),
    ),
  );
  act(() => onCapturedFiles.mock.lastCall![0].open("a.bib"));
  await screen.findByText("a.bib");
  expect(onCapturedFiles).toHaveBeenLastCalledWith(null);
  fireEvent.click(screen.getByRole("button", { name: "Return to document" }));
  expect(onCapturedFiles.mock.lastCall![0]).not.toBeNull();
});
