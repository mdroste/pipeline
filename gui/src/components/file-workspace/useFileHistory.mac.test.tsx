// The keys for the previous and next file on a Mac, with the real editor: its
// own keys for Option and an arrow stay, so Control and Command take over.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import FileWorkspace from "./FileWorkspace";

vi.mock("../../lib/platform", async (original) => ({
  ...(await original<typeof import("../../lib/platform")>()),
  isMac: true,
}));

beforeAll(() => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
});

it("steps through files from their text with Control, Command and an arrow", async () => {
  const outside = vi.fn();
  render(
    <div onKeyDown={outside}>
      <FileWorkspace
        adapter={{
          id: "mac-history",
          read: async (path) => ({
            path,
            hash: path,
            bytes: 1,
            text: "See \\ref{a}",
            base64: null,
            mime: "text/plain",
            editable: true,
            truncated: false,
            externalPath: null,
          }),
        }}
        paths={["a.py", "main.tex", "z.py"]}
        initial={{ path: "a.py" }}
      />
    </div>,
  );
  const editor = (path: string) =>
    screen.findByLabelText(`Source editor: ${path}`, {}, { timeout: 15_000 });
  const press = (from: Element, key: string) =>
    fireEvent.keyDown(from, { key, ctrlKey: true, metaKey: true });
  await editor("a.py");
  for (const path of ["main.tex", "z.py"]) {
    fireEvent.click(await screen.findByRole("treeitem", { name: path }));
    await editor(path);
  }
  // Option moves by word in the text, and takes no file with it.
  fireEvent.keyDown(await editor("z.py"), { key: "ArrowLeft", altKey: true });
  await act(async () => {});
  await editor("z.py");

  outside.mockClear();
  press(await editor("z.py"), "ArrowLeft");
  // A manuscript’s editor goes back itself, and hears the same keys.
  press(await editor("main.tex"), "ArrowLeft");
  await editor("a.py");
  // Nothing is left to go back to, and the tab list does not take the arrow.
  const first = screen.getByRole("tab", { name: "a.py" });
  first.focus();
  press(first, "ArrowLeft");
  expect(first).toHaveFocus();
  expect(outside).not.toHaveBeenCalled();
  press(await editor("a.py"), "ArrowRight");
  press(await editor("main.tex"), "ArrowRight");
  await editor("z.py");

  fireEvent.contextMenu(screen.getByRole("tab", { name: "z.py" }));
  expect(
    screen.getByRole("menuitem", { name: /^Previous file/ }),
  ).toHaveTextContent("⌃⌘←");
  expect(
    screen.getByRole("menuitem", { name: /^Next file/ }),
  ).toHaveTextContent("⌃⌘→");
});
