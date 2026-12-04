import { act, fireEvent, render, screen } from "@testing-library/react";
import { memo } from "react";
import { expect, it, vi } from "vitest";
import FileWorkspace from "./FileWorkspace";
import type { FilePreview } from "../../lib/fileWorkspaceClient";

const browserRenders = vi.hoisted(() => vi.fn());
vi.mock("./FileBrowser", () => ({
  default: memo(function FileBrowser() {
    browserRenders();
    return <div>Files</div>;
  }),
}));
vi.mock("./SourceEditor", () => ({
  default: ({
    value,
    onChange,
    label,
  }: {
    value: string;
    onChange: (s: string) => void;
    label: string;
  }) => (
    <textarea
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));
vi.mock("../DialogService", () => ({
  confirmDialog: vi.fn(),
  promptDialog: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("../../lib/fileDrop", () => ({
  onFileDrop: async () => () => undefined,
}));
vi.mock("../ReportViewer", () => ({
  default: ({ markdown }: { markdown: string }) => <div>{markdown}</div>,
}));
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (token: string) => `stream://${token}`,
  invoke: vi.fn(),
}));

const file = (path: string): FilePreview => ({
  path,
  hash: "first",
  text: "Original",
  bytes: 8,
  base64: null,
  mime: "text/plain",
  editable: true,
  truncated: false,
  externalPath: null,
  stamp: "stamp-1",
});

it("does not redraw the file list while a draft is typed", async () => {
  render(
    <FileWorkspace
      adapter={{ id: "typing", read: async (path) => file(path) }}
      paths={["main.tex", "refs.bib"]}
      initial={{ path: "main.tex" }}
      initialFileListOpen
    />,
  );
  const editor = await screen.findByLabelText("Source editor: main.tex");
  await act(async () => {});
  expect(screen.getByText("Files")).toBeInTheDocument();
  const before = browserRenders.mock.calls.length;
  for (const text of ["O", "On", "One"])
    fireEvent.change(editor, { target: { value: text } });
  expect(editor).toHaveValue("One");
  expect(browserRenders).toHaveBeenCalledTimes(before);
});
