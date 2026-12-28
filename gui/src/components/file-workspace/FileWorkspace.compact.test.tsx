import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useRef } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";
import FileWorkspace from "./FileWorkspace";

let width = 560;
vi.mock("../../hooks/useContainerWidth", () => ({
  default: function useMockContainerWidth() {
    return [useRef(null), width];
  },
}));
vi.mock("./SourceEditor", () => ({
  default: ({
    label,
    value,
    onChange,
  }: {
    label: string;
    value: string;
    onChange: (text: string) => void;
  }) => (
    <textarea
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));
const adapter: FileAdapter = {
  id: "compact",
  read: async (path) => ({
    path,
    hash: "original",
    text: "x = 1",
    bytes: 5,
    base64: null,
    mime: "text/plain",
    editable: true,
    truncated: false,
    externalPath: null,
  }),
};
const paths = ["a.py", "b.py"];
const search = () => screen.getByLabelText("Find a file");
const open = (path: string) => {
  fireEvent.change(search(), { target: { value: path } });
  fireEvent.keyDown(search(), { key: "Enter" });
};
beforeEach(() => {
  localStorage.clear();
  width = 560;
});

it("shares a single tree between the empty pane and quick open, preserving the wide preference", async () => {
  const files = () => (
    <FileWorkspace
      adapter={adapter}
      paths={paths}
      initialFileListOpen={false}
    />
  );
  const { rerender } = render(files());
  const input = search();
  expect(screen.getByRole("tree")).toBeVisible();
  expect(screen.queryByText("No file open.")).toBeNull();
  expect(screen.queryByLabelText("Close file list")).toBeNull();
  fireEvent.keyDown(window, { key: "p", ctrlKey: true });
  await waitFor(() => expect(search()).toHaveFocus());
  fireEvent.change(search(), { target: { value: "absent" } });
  expect(screen.getByText("No file names match.")).toBeVisible();
  open("a.py");
  const editor = await screen.findByLabelText("Source editor: a.py");
  expect(screen.getByRole("tab", { name: "a.py" })).toHaveFocus();
  expect(search()).not.toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Show file list" }));
  expect(screen.getByLabelText("Close file list")).toBeVisible();
  fireEvent.keyDown(search(), { key: "Escape" });
  expect(search()).not.toBeVisible();
  fireEvent.change(editor, { target: { value: "draft" } });
  for (width of [813, 879, 880, 881, 560]) {
    rerender(files());
    expect(editor).toBeVisible();
    expect(editor).toHaveValue("draft");
    expect(search()).not.toBeVisible();
  }
  fireEvent.change(editor, { target: { value: "x = 1" } });
  fireEvent.click(screen.getByLabelText("Close a.py"));
  expect(screen.getByRole("tree")).toBeVisible();
  expect(screen.queryByLabelText("Close file list")).toBeNull();
  width = 880;
  rerender(files());
  expect(search()).not.toBeVisible();
  expect(screen.getByText("No file open.")).toBeVisible();
  expect(search()).toBe(input);
});

it("keeps restored files and explicit links ahead of the compact picker", async () => {
  width = 813;
  const first = render(<FileWorkspace adapter={adapter} paths={paths} />);
  open("a.py");
  await screen.findByLabelText("Source editor: a.py");
  first.unmount();
  const restored = render(<FileWorkspace adapter={adapter} paths={paths} />);
  expect(search()).not.toBeVisible();
  await screen.findByLabelText("Source editor: a.py");
  restored.unmount();
  render(
    <FileWorkspace
      adapter={adapter}
      paths={paths}
      initial={{ path: "b.py", line: 1 }}
    />,
  );
  expect(search()).not.toBeVisible();
  await screen.findByLabelText("Source editor: b.py");
});

it("shows a failed first open alongside the searchable list", async () => {
  render(
    <FileWorkspace
      adapter={{
        ...adapter,
        read: async () => {
          throw new Error("Unavailable folder");
        },
      }}
      paths={paths}
    />,
  );
  open("b.py");
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Unavailable folder",
  );
  expect(search()).toBeVisible();
});
