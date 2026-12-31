import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, expect, it, vi } from "vitest";
import { redo, undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { createRef, useRef, useState } from "react";
import SourceEditor, { type SourceEditorHandle } from "./SourceEditor";
import { Menu } from "../../ui";
import {
  createViewerMenu,
  PaneMenuGroups,
  PaneToolsContext,
} from "./PaneTools";
import tauriConfig from "../../../src-tauri/tauri.conf.json";
import { fileLanguage, texCompletions } from "../../lib/fileLanguages";
import { highlightedSource } from "../../lib/codeHighlight";
beforeAll(() => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
});
it("keeps highlighting, edits, navigation and read-only behavior in the same editor", async () => {
  const change = vi.fn();
  const ref = createRef<SourceEditorHandle>();
  const { rerender } = render(
    <SourceEditor
      ref={ref}
      path="estimate.do"
      value={"local x 1\nreg y x"}
      onChange={change}
    />,
  );
  const element = screen.getByRole("textbox", { name: "Source editor" });
  const view = EditorView.findFromDOM(element)!;
  await act(async () => {
    view.dispatch({ changes: { from: 0, to: 5, insert: "global" } });
  });
  expect(change).toHaveBeenCalledWith("global x 1\nreg y x");
  act(() => ref.current?.goToLine(2));
  expect(view.state.selection.main.head).toBe(11);
  rerender(
    <SourceEditor
      ref={ref}
      path="estimate.do"
      value={"global x 1\nreg y x"}
      readOnly
      onChange={change}
    />,
  );
  expect(view.state.readOnly).toBe(true);
});
it("puts Wrap lines and the language in the menu of the pane it is in", async () => {
  const user = userEvent.setup();
  const menu = createViewerMenu();
  function Pane() {
    const [open, setOpen] = useState(false);
    const button = useRef<HTMLButtonElement>(null);
    return (
      <PaneToolsContext.Provider value={{ slot: null, menu, size: "sm" }}>
        <button ref={button} onClick={() => setOpen(true)}>
          More
        </button>
        <Menu
          open={open}
          onClose={() => setOpen(false)}
          anchorRef={button}
          label="More"
        >
          <PaneMenuGroups menu={menu} groups={[]} />
        </Menu>
        <SourceEditor path="estimate.do" value="local x 1" />
      </PaneToolsContext.Provider>
    );
  }
  const { container } = render(<Pane />);
  const more = () => user.click(screen.getByRole("button", { name: "More" }));
  await more();
  expect(screen.queryByRole("menuitem", { name: /reference/ })).toBeNull();
  const wrap = () => screen.getByRole("menuitemradio", { name: "Wrap lines" });
  const wrapped = wrap().getAttribute("aria-checked");
  await user.click(wrap());
  expect(screen.queryByRole("menu")).toBeNull();
  expect(Boolean(container.querySelector(".cm-lineWrapping"))).toBe(
    wrapped === "false",
  );
  await more();
  expect(wrap()).not.toHaveAttribute("aria-checked", wrapped);
  await user.click(screen.getByRole("menuitem", { name: "Language" }));
  expect(
    screen.getByRole("menuitemradio", { name: "Stata", checked: true }),
  ).toBeVisible();
  await user.click(screen.getByRole("menuitemradio", { name: "Python" }));
  await more();
  await user.click(screen.getByRole("menuitem", { name: "Language" }));
  expect(
    screen.getByRole("menuitemradio", { name: "Python", checked: true }),
  ).toBeVisible();
});
it("uses explicit academic language grammars and project citation/label completions", () => {
  for (const [path, language] of [
    ["x.do", "stata"],
    ["x.ado", "stata"],
    ["x.R", "r"],
    ["x.jl", "julia"],
    ["x.m", "matlab"],
    ["x.tex", "latex"],
  ])
    expect(fileLanguage(path)).toBe(language);
  expect(highlightedSource("local x 1\nregress y x", "stata")).toContain(
    "hljs-",
  );
  expect(
    texCompletions(["\\label{eq:euler}", "@article{farhi2019, title={Paper}}"]),
  ).toEqual(
    expect.arrayContaining([
      { label: "eq:euler", type: "constant" },
      { label: "farhi2019", type: "keyword" },
    ]),
  );
});

it.each([
  ["analysis.c", "c", "int main(void) { return 0; }", "return"],
  ["analysis.py", "python", "def ols(x):\n    return x", "def"],
  ["analysis.R", "r", 'fit <- lm(y ~ x)\nprint("done")', '"done"'],
  ["analysis.jl", "julia", "function ols(x)\n  return x\nend", "function"],
  ["analysis.m", "matlab", "% note\nfunction y = f(x)\nend", "% note"],
  ["analysis.rs", "rust", "fn main() { let x = 1; }", "fn"],
  ["analysis.js", "javascript", "const x = 1;", "const"],
  ["page.html", "xml", '<a href="#">link</a>', "a"],
  ["page.htm", "xml", '<a href="#">link</a>', "a"],
  ["paper.tex", "latex", "% note\n\\section{Intro}", "% note"],
  ["paper.ltx", "latex", "% note\n\\section{Intro}", "% note"],
  ["query.sql", "sql", "SELECT id FROM users;", "SELECT"],
  ["analysis.do", "stata", "tabulate state", "tabulate"],
  ["analysis.do", "stata", "display .5", ".5"],
  ["analysis.do", "stata", "display `controls'", "`controls'"],
  ["analysis.cpp", "cpp", "int main() { return 0; }", "return"],
])(
  "colors %s as %s in the editor (%j)",
  async (path, language, code, token) => {
    expect(fileLanguage(path)).toBe(language);
    expect(highlightedSource(code, language)).toContain("hljs-");
    const { container } = render(<SourceEditor path={path} value={code} />);
    // Language support loads lazily, which is slow on an uncached first run.
    await waitFor(
      () =>
        expect(
          [...container.querySelectorAll(".cm-line span[class]")].map(
            (span) => span.textContent,
          ),
        ).toContain(token),
      { timeout: 4000 },
    );
  },
);

it.each(["\n", "\r\n"])(
  "keeps a second editor’s cursor when the same file is edited elsewhere (%j)",
  (separator) => {
    const source = ["one", "two", "three 😀 end"].join(separator);
    const editors = (value: string) => (
      <>
        <SourceEditor path="same.tex" label="First" value={value} />
        <SourceEditor path="same.tex" label="Second" value={value} />
      </>
    );
    const { rerender } = render(editors(source));
    const [first, second] = ["First", "Second"].map((name) =>
      EditorView.findFromDOM(screen.getByRole("textbox", { name }))!,
    );
    const cursor = second.state.doc.line(2).from + 1;
    act(() => second.dispatch({ selection: { anchor: cursor } }));
    act(() => first.dispatch({ changes: { from: 0, insert: "X" } }));
    rerender(editors(first.state.sliceDoc()));
    expect(second.state.sliceDoc()).toBe(`X${source}`);
    expect(second.state.selection.main.head).toBe(cursor + 1);
    // An emoji edit must not split the surrogate pair shared by both texts.
    const emoji = first.state.doc.toString().indexOf("😀");
    act(() =>
      first.dispatch({
        changes: { from: emoji, to: emoji + 2, insert: "😁" },
      }),
    );
    rerender(editors(first.state.sliceDoc()));
    expect(second.state.sliceDoc()).toBe(`X${source}`.replace("😀", "😁"));
    expect(second.state.selection.main.head).toBe(cursor + 1);
  },
);

it("keeps keystrokes typed before the owner hands an older value back", () => {
  const { rerender } = render(<SourceEditor path="a.tex" value="" />);
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  const type = (text: string) =>
    act(() =>
      view.dispatch({
        changes: { from: view.state.doc.length, insert: text },
      }),
    );
  type("a");
  type("b");
  type("c");
  rerender(<SourceEditor path="a.tex" value="a" />);
  expect(view.state.sliceDoc()).toBe("abc");
  rerender(<SourceEditor path="a.tex" value="abc" />);
  expect(view.state.sliceDoc()).toBe("abc");
  // A real change from outside, such as a discarded draft, still applies.
  rerender(<SourceEditor path="a.tex" value="" />);
  expect(view.state.sliceDoc()).toBe("");
});

it("reports the researcher’s edits, never text its owner handed in", () => {
  const change = vi.fn();
  const editor = (value: string) => (
    <SourceEditor path="a.tex" value={value} onChange={change} />
  );
  const { rerender } = render(editor("first"));
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  rerender(editor("first second"));
  expect(view.state.sliceDoc()).toBe("first second");
  expect(change).not.toHaveBeenCalled();
  act(() => view.dispatch({ changes: { from: 0, insert: "the " } }));
  expect(change).toHaveBeenCalledTimes(1);
  expect(change).toHaveBeenLastCalledWith("the first second");
});

it("reveals requested lines without taking focus, and focuses only for explicit Go to line", () => {
  const ref = createRef<SourceEditorHandle>();
  const value = "first\nsecond\nthird";
  const { rerender } = render(
    <>
      <input aria-label="Source line" />
      <SourceEditor ref={ref} path="paper.tex" value={value} />
    </>,
  );
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  const field = screen.getByLabelText("Source line");
  act(() => field.focus());
  expect(view.state.selection.main.head).toBe(0);
  const request = { line: 3 };
  const show = (reveal: { line: number }) => (
    <>
      <input aria-label="Source line" />
      <SourceEditor ref={ref} path="paper.tex" value={value} reveal={reveal} />
    </>
  );
  rerender(show(request));
  expect(view.state.selection.main.head).toBe(13);
  expect(field).toHaveFocus();
  act(() => view.dispatch({ selection: { anchor: 0 } }));
  rerender(show(request));
  expect(view.state.selection.main.head).toBe(0);
  rerender(show({ line: 3 }));
  expect(view.state.selection.main.head).toBe(13);
  expect(field).toHaveFocus();
  act(() => ref.current?.goToLine(2));
  expect(view.state.selection.main.head).toBe(6);
  expect(view.hasFocus).toBe(true);
});

it.each(["\n", "\r\n"])(
  "preserves %j separators and exact Unicode selection offsets",
  async (separator) => {
    const source = `αlpha${separator}βeta 😀${separator}last${separator}`;
    const change = vi.fn();
    const select = vi.fn();
    const { rerender } = render(
      <SourceEditor
        path="unicode.txt"
        value={source}
        onChange={change}
        onSelection={select}
      />,
    );
    const view = EditorView.findFromDOM(
      screen.getByRole("textbox", { name: "Source editor" }),
    )!;
    const second = view.state.doc.line(2);
    const third = view.state.doc.line(3);
    act(() =>
      view.dispatch({ selection: { anchor: second.from, head: third.to } }),
    );
    const selection = select.mock.lastCall![0];
    expect(selection.text).toBe(`βeta 😀${separator}last`);
    expect(source.slice(selection.start, selection.end)).toBe(selection.text);
    const bytes = new TextEncoder().encode(source);
    const start = new TextEncoder().encode(
      source.slice(0, selection.start),
    ).length;
    const end = new TextEncoder().encode(source.slice(0, selection.end)).length;
    expect(new TextDecoder().decode(bytes.slice(start, end))).toBe(
      selection.text,
    );
    act(() =>
      view.dispatch({
        changes: { from: second.from, to: second.from + 1, insert: "B" },
      }),
    );
    const edited = source.replace("β", "B");
    expect(change).toHaveBeenLastCalledWith(edited);
    rerender(
      <SourceEditor
        path="unicode.txt"
        value={edited}
        onChange={change}
        onSelection={select}
      />,
    );
    expect(view.state.sliceDoc()).toBe(edited);
    // External reload may deliberately change the file's newline convention.
    const reloaded = "new\r\nfile\r\n";
    rerender(
      <SourceEditor
        path="unicode.txt"
        value={reloaded}
        onChange={change}
        onSelection={select}
      />,
    );
    expect(view.state.sliceDoc()).toBe(reloaded);
  },
);
it("gives each line of a file with mixed line endings its own editor line", () => {
  const change = vi.fn();
  const ref = createRef<SourceEditorHandle>();
  const value = "first\r\nsecond\nthird\nfourth\r\nfifth";
  render(
    <SourceEditor ref={ref} path="mixed.do" value={value} onChange={change} />,
  );
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  expect(view.state.doc.lines).toBe(5);
  expect(view.state.doc.line(3).text).toBe("third");
  act(() => ref.current!.goToLine(4));
  expect(view.state.doc.lineAt(view.state.selection.main.head).text).toBe(
    "fourth",
  );
});

it("keeps each line's own ending when a file with mixed line endings is edited", () => {
  const change = vi.fn();
  const select = vi.fn();
  const source = "one\r\ntwo\nthree\r\nfour\nfive";
  const editor = (value: string) => (
    <SourceEditor
      path="mixed.tex"
      value={value}
      onChange={change}
      onSelection={select}
    />
  );
  const { rerender } = render(editor(source));
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  const text = () => change.mock.lastCall![0];
  // Positions count the endings above them as the file has them.
  const at = (line: number) => view.state.doc.line(line);
  act(() =>
    view.dispatch({ selection: { anchor: at(3).from, head: at(4).to } }),
  );
  const passage = select.mock.lastCall![0];
  expect(passage).toMatchObject({ text: "three\r\nfour", line: 3 });
  expect(source.slice(passage.start, passage.end)).toBe(passage.text);

  act(() => view.dispatch({ changes: { from: 0, insert: "0" } }));
  expect(text()).toBe(`0${source}`);
  act(() => void undo(view));
  expect(text()).toBe(source);
  // A new line ends like the one it was typed in, and joined lines lose only
  // the ending between them. Undo brings that ending back.
  act(() => view.dispatch({ changes: { from: 1, insert: "\r\n" } }));
  expect(text()).toBe(source.replace("o", "o\r\n"));
  act(() => void undo(view));
  act(() => view.dispatch({ changes: { from: at(2).to, to: at(3).from } }));
  expect(text()).toBe("one\r\ntwothree\r\nfour\nfive");
  act(() => void undo(view));
  expect(text()).toBe(source);
  act(() => void redo(view));
  expect(text()).toBe("one\r\ntwothree\r\nfour\nfive");

  // A reload brings its own endings, and a passage it names is found in them.
  const reloaded = "one\ntwo\r\nthree\r\n";
  rerender(editor(reloaded));
  rerender(
    <SourceEditor
      path="mixed.tex"
      value={reloaded}
      onChange={change}
      reveal={{ start: 9, end: 14 }}
    />,
  );
  const { from, to } = view.state.selection.main;
  expect(view.state.sliceDoc(from, to)).toBe("three");
  act(() => view.dispatch({ changes: { from: 0, insert: "0" } }));
  expect(text()).toBe(`0${reloaded}`);
});

it("keeps line endings converted outside when an earlier edit is undone", () => {
  const change = vi.fn();
  const editor = (value: string) => (
    <SourceEditor path="mixed.tex" value={value} onChange={change} />
  );
  const { rerender } = render(editor("one\r\ntwo\nthree"));
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  const text = () => change.mock.lastCall![0];
  act(() => view.dispatch({ changes: { from: 1, insert: "\r\n" } }));
  rerender(editor(text()));
  // Another program gives every line the same ending, and changes nothing else.
  rerender(editor("o\nne\ntwo\nthree"));
  act(() => void undo(view));
  expect(text()).toBe("one\ntwo\nthree");
  act(() => void redo(view));
  expect(text()).toBe("o\nne\ntwo\nthree");
});

it("quotes a passage of a file with mixed line endings as the file has it", () => {
  const review = vi.fn();
  const source = "one\r\ntwo\nthree\r\nfour";
  render(
    <SourceEditor path="mixed.tex" value={source} onReviewSelection={review} />,
  );
  const element = screen.getByRole("textbox", { name: "Source editor" });
  const view = EditorView.findFromDOM(element)!;
  act(() =>
    view.dispatch({
      selection: {
        anchor: view.state.doc.line(2).from,
        head: view.state.doc.line(3).to,
      },
    }),
  );
  fireEvent.keyDown(element, { key: "F10", shiftKey: true });
  fireEvent.click(screen.getByRole("menuitem", { name: "Add note…" }));
  expect(review).toHaveBeenCalledWith({
    intent: "comment",
    anchor: {
      quote: "two\nthree",
      start: 5,
      end: 14,
      line: 2,
      before: "one\r\n",
      after: "\r\nfour",
    },
  });
});
it.each([
  ["p1\np2\n", "one\r\ntwo\r\n", "\r\n"],
  ["p1\r\np2\r\n", "one\ntwo\n", "\n"],
])(
  "gives pasted and inserted text the file’s own line endings (%j into %j)",
  (pasted, file, ending) => {
    const change = vi.fn();
    const ref = createRef<SourceEditorHandle>();
    render(
      <SourceEditor
        ref={ref}
        path="paper.tex"
        value={file}
        onChange={change}
      />,
    );
    const element = screen.getByRole("textbox", { name: "Source editor" });
    const view = EditorView.findFromDOM(element)!;
    const paste = Object.assign(
      new Event("paste", { bubbles: true, cancelable: true }),
      {
        clipboardData: {
          getData: (type: string) => (type === "text/plain" ? pasted : ""),
          types: ["text/plain"],
        },
      },
    );
    act(() => void element.dispatchEvent(paste));
    expect(change).toHaveBeenLastCalledWith(
      ["p1", "p2", "one", "two", ""].join(ending),
    );
    act(() => void undo(view));
    expect(change).toHaveBeenLastCalledWith(file);
    act(() => void redo(view));
    act(() => ref.current!.insertText(pasted));
    expect(change).toHaveBeenLastCalledWith(
      ["p1", "p2", "p1", "p2", "one", "two", ""].join(ending),
    );
    expect(view.state.doc.lines).toBe(7);
  },
);
it("gives CodeMirror the page’s style nonce so the packaged app’s CSP admits its layout", () => {
  // Tauri adds its per-load nonce to style-src only. A style-src-elem directive
  // would block CodeMirror's runtime styles and leave the text below the gutter.
  expect(tauriConfig.app.security.csp).not.toMatch(/style-src-elem/);
  const page = document.createElement("style");
  page.setAttribute("nonce", "page-nonce");
  document.head.append(page);
  try {
    render(<SourceEditor path="paper/main.tex" value={"\section{A}"} />);
    const view = EditorView.findFromDOM(
      screen.getByRole("textbox", { name: "Source editor" }),
    )!;
    expect(view.state.facet(EditorView.cspNonce)).toBe("page-nonce");
    const layout = [...document.head.querySelectorAll("style")].find(
      (style) => style !== page && style.textContent?.includes(".cm-scroller"),
    );
    expect(layout?.getAttribute("nonce")).toBe("page-nonce");
  } finally {
    page.remove();
  }
});

it("opens passage actions on a source selection and leaves ordinary editor clicks alone", async () => {
  const review = vi.fn(),
    content = "Draft\r\n𝛽 may vary.";
  const { rerender } = render(
    <SourceEditor path="main.tex" value={content} onReviewSelection={review} />,
  );
  const editor = screen.getByRole("textbox", { name: "Source editor" });
  const view = EditorView.findFromDOM(editor)!;
  act(() =>
    view.dispatch({ selection: { anchor: 6, head: view.state.doc.length } }),
  );
  const pos = vi.spyOn(view, "posAtCoords").mockReturnValue(1);
  fireEvent.contextMenu(editor, { clientX: 4, clientY: 12 });
  expect(screen.queryByRole("menu")).toBeNull();
  pos.mockReturnValue(7);
  fireEvent.contextMenu(editor, { clientX: 9, clientY: 40 });
  expect(screen.getByRole("menuitem", { name: "Paste" })).toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Suggest a revision…" }),
  );
  expect(review).toHaveBeenCalledWith({
    intent: "revise",
    anchor: expect.objectContaining({
      start: 7,
      end: content.length,
      quote: "𝛽 may vary.",
    }),
  });
  rerender(
    <SourceEditor
      path="main.tex"
      value={content}
      readOnly
      onReviewSelection={review}
    />,
  );
  fireEvent.keyDown(editor, { key: "F10", shiftKey: true });
  expect(screen.queryByRole("menuitem", { name: "Cut" })).toBeNull();
  expect(
    screen.queryByRole("menuitem", { name: "Suggest a revision…" }),
  ).toBeNull();
  fireEvent.click(screen.getByRole("menuitem", { name: "Add note…" }));
  expect(review).toHaveBeenLastCalledWith({
    intent: "comment",
    anchor: expect.objectContaining({ quote: "𝛽 may vary." }),
  });
});

it("offers every definition without jumping when a label is ambiguous or the index is partial", async () => {
  const source = "\\ref{a} \\input{part} \\label{a} \\input{missing}";
  const jump = vi.fn();
  const read = vi.fn(async (path: string) => {
    if (path === "part.tex") return { text: "\\label{a}" };
    throw new Error("missing");
  });
  render(
    <SourceEditor
      path="doc/main.tex"
      value={source}
      references={{
        scope: "doc",
        path: "main.tex",
        root: "main.tex",
        paths: ["main.tex", "part.tex"],
        setRoot: vi.fn(),
        draft: false,
        read,
        jump,
      }}
    />,
  );
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "F12" });
  expect(await screen.findByText("a · 2 definitions found")).toBeVisible();
  expect(screen.getByText("Partial index")).toBeVisible();
  expect(screen.getByText("1 issue")).toBeVisible();
  expect(screen.getByRole("button", { name: "main.tex:1" })).toBeVisible();
  expect(jump).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "part.tex:1" }));
  expect(jump).toHaveBeenCalledWith(
    { path: "part.tex", line: 1, start: 7, end: 8 },
    expect.objectContaining({ path: "main.tex" }),
  );
});

it("looks up the reference under a right-click, with nothing selected", async () => {
  const content = "\\label{a}\nSee \\ref{a}.";
  const read = vi.fn(async () => ({ text: content }));
  render(
    <SourceEditor
      path="main.tex"
      value={content}
      onChange={vi.fn()}
      references={{
        scope: "",
        path: "main.tex",
        root: "main.tex",
        paths: ["main.tex"],
        setRoot: vi.fn(),
        draft: false,
        read,
        jump: vi.fn(),
      }}
    />,
  );
  const editor = screen.getByRole("textbox");
  const view = EditorView.findFromDOM(editor)!;
  const at = content.lastIndexOf("a}");
  vi.spyOn(view, "posAtCoords").mockReturnValue(at);
  fireEvent.contextMenu(editor, { clientX: 9, clientY: 40 });
  expect(view.state.selection.main.head).toBe(at);
  expect(screen.getByRole("menu", { name: "Source text" })).toBeVisible();
  expect(screen.queryByRole("menuitem", { name: "Copy" })).toBeNull();
  expect(screen.getByRole("menuitem", { name: "Paste" })).toBeVisible();
  fireEvent.click(screen.getByRole("menuitem", { name: /^Find uses/ }));
  expect(await screen.findByText("a · 1 use found")).toBeVisible();
  await waitFor(() => expect(editor).toHaveFocus());
  fireEvent.click(screen.getByRole("button", { name: "Close preview" }));
  expect(
    screen.queryByRole("region", { name: "Reference preview" }),
  ).toBeNull();
});

it("ignores an abandoned lookup and jumps directly to a unique citation by keyboard", async () => {
  const jump = vi.fn();
  const back = vi.fn();
  let finish!: (value: { text: string }) => void;
  const read = vi
    .fn()
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    )
    .mockResolvedValue({ text: "@article{key, title={Current draft}}" });
  render(
    <SourceEditor
      path="doc/main.tex"
      value={"\\cite{key}\\bibliography{refs}"}
      references={{
        scope: "doc",
        path: "main.tex",
        root: "main.tex",
        paths: ["main.tex"],
        setRoot: vi.fn(),
        draft: false,
        read,
        jump,
        back,
      }}
    />,
  );
  const editor = screen.getByRole("textbox");
  fireEvent.keyDown(editor, { key: "F12" });
  await waitFor(() => expect(read).toHaveBeenCalledTimes(1));
  fireEvent.keyDown(editor, { key: "Escape" });
  await act(async () => finish({ text: "@article{key, title={Old draft}}" }));
  expect(jump).not.toHaveBeenCalled();
  fireEvent.keyDown(editor, { key: "F12" });
  await waitFor(() => expect(jump).toHaveBeenCalledTimes(1));
  expect(jump.mock.calls[0][0]).toEqual({
    path: "refs.bib",
    line: 1,
    start: 9,
    end: 12,
  });
  fireEvent.keyDown(editor, { key: "ArrowLeft", altKey: true });
  expect(back).toHaveBeenCalledTimes(1);
});
