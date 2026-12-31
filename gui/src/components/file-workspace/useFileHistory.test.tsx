import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import FileWorkspace from "./FileWorkspace";
import { fileStepForKey } from "./useFileHistory";
import type { FilePreview } from "../../lib/fileWorkspaceClient";

vi.mock("./SourceEditor", () => ({
  default: ({ label }: { label: string }) => (
    <div className="cm-editor">
      <div role="textbox" tabIndex={0} aria-label={label} />
    </div>
  ),
}));
beforeEach(() => localStorage.clear());

const file = async (path: string): Promise<FilePreview> => ({
  path,
  hash: path,
  bytes: 1,
  text: path,
  base64: null,
  mime: "text/plain",
  editable: true,
  truncated: false,
  externalPath: null,
});
const shown = () =>
  screen
    .getAllByRole("tab")
    .find((tab) => tab.getAttribute("aria-selected") === "true")?.textContent;

it("steps through the visited files with Alt and an arrow, or from a tab’s menu", async () => {
  const outside = vi.fn();
  render(
    <div onKeyDown={outside}>
      <FileWorkspace
        adapter={{ id: "history", read: file }}
        paths={["a.py", "b.py", "main.tex"]}
        initial={{ path: "a.py" }}
      />
    </div>,
  );
  // The first file opened loads the lazy editor and pane.
  await screen.findByLabelText("Source editor: a.py", {}, { timeout: 15_000 });
  const press = (from: Element, key: string) =>
    fireEvent.keyDown(from, { key, altKey: true });
  // With nothing to go back to, the key is left for the window.
  // Neither the tab list nor the file list takes it as a plain arrow.
  expect(press(screen.getByRole("tab", { name: "a.py" }), "ArrowLeft")).toBe(
    true,
  );
  expect(
    press(await screen.findByRole("treeitem", { name: "a.py" }), "ArrowLeft"),
  ).toBe(true);
  expect(outside).toHaveBeenCalledTimes(2);
  for (const path of ["b.py", "main.tex"]) {
    fireEvent.click(await screen.findByRole("treeitem", { name: path }));
    await screen.findByLabelText(`Source editor: ${path}`);
  }
  outside.mockClear();
  // The manuscript’s own editor handles going back.
  press(screen.getByLabelText("Source editor: main.tex"), "ArrowLeft");
  expect(shown()).toBe("main.tex");
  expect(outside).toHaveBeenCalledTimes(1);
  outside.mockClear();
  // A field keeps its keys.
  press(screen.getByLabelText("Find a file"), "ArrowLeft");
  expect(shown()).toBe("main.tex");
  outside.mockClear();
  press(screen.getByRole("tab", { name: "main.tex" }), "ArrowLeft");
  await screen.findByLabelText("Source editor: b.py");
  press(screen.getByLabelText("Source editor: b.py"), "ArrowLeft");
  await screen.findByLabelText("Source editor: a.py");
  expect(outside).not.toHaveBeenCalled();

  fireEvent.contextMenu(screen.getByRole("tab", { name: "a.py" }));
  const item = (name: RegExp) => screen.getByRole("menuitem", { name });
  expect(item(/^Previous file/)).toBeDisabled();
  expect(item(/^Next file/)).toBeEnabled();
  fireEvent.click(item(/^Next file/));
  await waitFor(() => expect(shown()).toBe("b.py"));
});

it("leaves Option and an arrow to an editor on a Mac, and takes Control and Command", () => {
  document.body.innerHTML =
    '<div class="cm-editor"><p></p></div><button></button><input />';
  const key = (target: Element | null, over = {}) => ({
    key: "ArrowRight",
    altKey: true,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    target,
    ...over,
  });
  const text = document.querySelector("p");
  const button = document.querySelector("button");
  expect(fileStepForKey(key(text), true)).toBeNull();
  expect(fileStepForKey(key(text), false)).toBe("forward");
  expect(fileStepForKey(key(button), true)).toBe("forward");
  expect(fileStepForKey(key(button, { key: "ArrowLeft" }), true)).toBe("back");
  expect(fileStepForKey(key(button, { shiftKey: true }), true)).toBeNull();
  expect(fileStepForKey(key(button, { altKey: false }), true)).toBeNull();
  const both = { altKey: false, ctrlKey: true, metaKey: true };
  expect(fileStepForKey(key(text, both), true)).toBe("forward");
  expect(fileStepForKey(key(text, both), false)).toBeNull();
  expect(fileStepForKey(key(text, { ...both, altKey: true }), true)).toBeNull();
  expect(
    fileStepForKey(key(text, { ...both, ctrlKey: false }), true),
  ).toBeNull();
  const field = document.querySelector("input");
  expect(fileStepForKey(key(field, both), true)).toBeNull();
});
