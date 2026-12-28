import { useState } from "react";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { FileDropEvent } from "../../lib/fileDrop";
import PaperSelector from "../PaperSelector";
import OptionalDocuments from "./OptionalDocuments";

const dialog = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: dialog }));
const listeners = vi.hoisted(() => new Set<(event: FileDropEvent) => void>());
vi.mock("../../lib/fileDrop", () => ({
  onFileDrop: async (handler: (event: FileDropEvent) => void) => {
    listeners.add(handler);
    return () => listeners.delete(handler);
  },
}));

function Picker({ batch = false }: { batch?: boolean }) {
  const [paths, setPaths] = useState<string[]>([]);
  return (
    <OptionalDocuments
      primary={["/draft.pdf"]}
      paths={paths}
      onChange={setPaths}
      batch={batch}
      disabled={false}
      available
    />
  );
}
beforeEach(() => {
  dialog.mockReset();
  listeners.clear();
});

it("adds files and folders as context and removes them individually", async () => {
  const user = userEvent.setup();
  render(<Picker batch />);
  dialog.mockResolvedValueOnce(["/figures.pdf", "/notes.md", "/figures.pdf"]);
  await user.click(screen.getByRole("button", { name: "Add files…" }));
  expect(dialog).toHaveBeenCalledWith({
    multiple: true,
    filters: [
      {
        name: "Documents, code and data",
        extensions: expect.arrayContaining([
          "pdf",
          "md",
          "txt",
          "do",
          "py",
          "csv",
          "jl",
          "ipynb",
        ]),
      },
    ],
  });
  expect(screen.getByRole("alert")).toHaveTextContent(/Skipped/);
  dialog.mockResolvedValueOnce(["/replication", "/archive/scripts"]);
  await user.click(screen.getByRole("button", { name: "Add folders…" }));
  expect(dialog).toHaveBeenCalledWith({ multiple: true, directory: true });
  expect(screen.getByText(/Every review in this batch/)).toBeVisible();
  expect(screen.getByText("scripts")).toHaveAttribute(
    "title",
    "/archive/scripts",
  );
  expect(screen.getAllByRole("listitem")).toHaveLength(4);
  await user.click(screen.getByRole("button", { name: "Remove figures.pdf" }));
  expect(screen.queryByText("figures.pdf")).toBeNull();
  expect(screen.getAllByRole("listitem")).toHaveLength(3);
});

it("keeps the main document and reference drop targets separate", async () => {
  const changed = vi.fn();
  render(
    <>
      <PaperSelector onPathChange={changed} disabled={false} />
      <Picker />
    </>,
  );
  const point = document.elementFromPoint;
  const drop = (target: Element, paths: string[]) => {
    document.elementFromPoint = () => target;
    act(() => {
      for (const receive of listeners)
        receive({ type: "drop", x: 1, y: 2, paths });
    });
  };
  try {
    drop(screen.getByText("Optional documents"), [
      "/draft.pdf",
      "/code",
      "/other.pdf",
    ]);
    expect(changed).not.toHaveBeenCalled();
    drop(screen.getByText("Drop files here"), ["/new.pdf"]);
    expect(changed).toHaveBeenCalledWith("/new.pdf");
    const list = within(screen.getByRole("list"));
    expect(list.getAllByRole("listitem")).toHaveLength(2);
    expect(list.getByText("code")).toBeVisible();
    expect(list.getByText("other.pdf")).toBeVisible();
  } finally {
    document.elementFromPoint = point;
  }
});

it("keeps the current list when a selection is too large or cancelled", async () => {
  const user = userEvent.setup();
  render(<Picker />);
  const files = screen.getByRole("button", { name: "Add files…" });
  dialog.mockResolvedValueOnce(["/alpha/data.txt", "/beta/data.txt"]);
  await user.click(files);
  expect(screen.getByText("/alpha/data.txt")).toBeVisible();
  dialog.mockResolvedValueOnce(
    Array.from({ length: 11 }, (_, i) => `/${i}.pdf`),
  );
  await user.click(files);
  expect(screen.getByRole("alert")).toHaveTextContent("up to 12");
  dialog.mockResolvedValueOnce(null);
  await user.click(files);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
});
