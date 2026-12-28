import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import ProjectDocuments from "./ProjectDocuments";
import type { SurfaceApi } from "./shared";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";

vi.mock("../WorkspaceContextTray", () => ({ addContextObject: vi.fn() }));
vi.mock("../../lib/projectClient", () => ({ projectClient: {} }));
vi.mock("../WorkspaceDocumentReader", () => ({
  default: ({
    revisionId,
    readonly,
  }: {
    revisionId: string;
    readonly?: boolean;
  }) => (
    <div data-testid="reader">
      {revisionId}
      {readonly ? " (pinned)" : ""}
    </div>
  ),
}));

const paper = (id: string, title: string) =>
  ({
    paper: { id: `paper-${id}`, title },
    revision: { id, capturedAt: "2026-10-01T00:00:00Z" },
  }) as PaperWithRevision;

const saveLayout = vi.fn();
function Harness() {
  const [revisionId, setRevisionId] = useState<string | null>("rev-a");
  const [pinnedRevision, setPinnedRevision] = useState<string | null>(null);
  const data = {
    ...makeProjectHome(),
    papers: [paper("rev-a", "Draft A"), paper("rev-b", "Draft B")],
  };
  return (
    <ProjectDocuments
      {...({
        workspaceId: "workspace",
        data,
        saveSettings: saveLayout,
        reportError: vi.fn(),
        openAnnotation: vi.fn(),
      } as unknown as SurfaceApi)}
      revisionId={revisionId}
      setRevisionId={setRevisionId}
      pinnedRevision={pinnedRevision}
      setPinnedRevision={setPinnedRevision}
      initialSelection={undefined}
      setInitialSelection={vi.fn()}
      pinnedSelection={undefined}
      selectionAction={null}
      selectionBody=""
      setSelectionBody={vi.fn()}
      onSelection={vi.fn()}
      onSubmitSelection={vi.fn()}
      onCancelSelection={vi.fn()}
      onImport={vi.fn()}
      onAddVersion={vi.fn()}
    />
  );
}

it("replaces the primary reader when another document is chosen during a comparison", async () => {
  render(<Harness />);
  await screen.findByText("rev-a");
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Compare" }));
  expect(screen.getAllByTestId("reader")).toHaveLength(1);
  fireEvent.click(
    screen.getByRole("button", { name: "Choose another version" }),
  );
  fireEvent.click(screen.getByRole("button", { name: /Draft B/ }));
  await waitFor(() =>
    expect(
      screen.getAllByTestId("reader").map((reader) => reader.textContent),
    ).toEqual(["rev-b", "rev-a (pinned)"]),
  );
  const readers = screen.getAllByTestId("reader");
  fireEvent.click(screen.getByRole("button", { name: "Swap" }));
  expect(screen.getAllByTestId("reader")[0]).toBe(readers[1]);
});

it("only shows comparison layout while comparing and saves the explicit choice", async () => {
  render(<Harness />);
  await screen.findByText("rev-a");
  expect(
    screen.queryByRole("combobox", { name: "Comparison layout" }),
  ).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Compare" }));
  fireEvent.click(screen.getByRole("combobox", { name: "Comparison layout" }));
  fireEvent.click(screen.getByRole("option", { name: "Layout: Stacked" }));
  expect(saveLayout).toHaveBeenLastCalledWith({ layout: "stacked" });
  fireEvent.click(screen.getByRole("button", { name: "Close comparison" }));
  expect(
    screen.queryByRole("combobox", { name: "Comparison layout" }),
  ).toBeNull();
});

it("shows every document after All documents and returns to the reader from a row", async () => {
  render(<Harness />);
  await screen.findByText("rev-a");
  fireEvent.click(screen.getByRole("button", { name: "All documents" }));
  const table = screen.getByRole("table", { name: "Documents" });
  expect(screen.getByTestId("reader")).not.toBeVisible();
  expect(
    screen.getByRole("button", { name: "Return to document" }),
  ).toBeVisible();
  fireEvent.click(within(table).getByRole("button", { name: "Draft B" }));
  await waitFor(() =>
    expect(screen.getByTestId("reader")).toHaveTextContent("rev-b"),
  );
  expect(screen.queryByRole("table")).toBeNull();
  expect(screen.getByTestId("reader")).toBeVisible();
});
