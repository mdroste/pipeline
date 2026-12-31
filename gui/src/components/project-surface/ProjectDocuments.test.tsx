import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { useEffect, useState } from "react";
import { expect, it, vi } from "vitest";
import ProjectDocuments from "./ProjectDocuments";
import type { CapturedFiles } from "../WorkspaceDocumentReader";
import type { SurfaceApi } from "./shared";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";

vi.mock("../WorkspaceContextTray", () => ({ addContextObject: vi.fn() }));
vi.mock("../../lib/projectClient", () => ({ projectClient: {} }));
const openCaptured = vi.hoisted(() => vi.fn());
vi.mock("../WorkspaceDocumentReader", () => ({
  default: function Reader({
    revisionId,
    readonly,
    onCapturedFiles,
  }: {
    revisionId: string;
    readonly?: boolean;
    onCapturedFiles?: (files: CapturedFiles | null) => void;
  }) {
    useEffect(() => {
      onCapturedFiles?.({
        paths: [`${revisionId}/main.tex`, `${revisionId}/refs.bib`],
        open: openCaptured,
      });
      return () => onCapturedFiles?.(null);
    }, [revisionId, onCapturedFiles]);
    return (
      <div data-testid="reader">
        {revisionId}
        {readonly ? " (pinned)" : ""}
      </div>
    );
  },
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

const more = () =>
  fireEvent.click(screen.getByRole("button", { name: "More actions" }));
const choose = (name: string, role = "menuitem") =>
  fireEvent.click(screen.getByRole(role, { name }));

it("replaces the primary reader when another document is chosen during a comparison", async () => {
  render(<Harness />);
  await screen.findByText("rev-a");
  more();
  choose("Compare");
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
  more();
  choose("Swap sides");
  expect(screen.getAllByTestId("reader")[0]).toBe(readers[1]);
  more();
  choose("Sync scrolling", "menuitemradio");
  more();
  expect(
    screen.getByRole("menuitemradio", { name: "Sync scrolling" }),
  ).toBeChecked();
});

it("only shows comparison layout while comparing and saves the explicit choice", async () => {
  render(<Harness />);
  await screen.findByText("rev-a");
  more();
  expect(screen.queryByRole("group", { name: "Layout" })).toBeNull();
  choose("Compare");
  more();
  // Nothing to swap or sync until a second version is chosen.
  expect(screen.queryByRole("menuitem", { name: "Swap sides" })).toBeNull();
  const layout = within(screen.getByRole("group", { name: "Layout" }));
  expect(layout.getByRole("menuitemradio", { name: "Auto" })).toBeChecked();
  fireEvent.click(layout.getByRole("menuitemradio", { name: "Stacked" }));
  expect(saveLayout).toHaveBeenLastCalledWith({ layout: "stacked" });
  fireEvent.click(screen.getByRole("button", { name: "Close comparison" }));
  more();
  expect(screen.queryByRole("group", { name: "Layout" })).toBeNull();
});

it("opens a captured file from the menu, of either copy in a comparison", async () => {
  render(<Harness />);
  await screen.findByText("rev-a");
  more();
  choose("Open a captured file…");
  const picker = () =>
    within(screen.getByRole("dialog", { name: "Open a captured file" }));
  fireEvent.change(
    picker().getByRole("searchbox", { name: "Find a captured file" }),
    { target: { value: "REFS" } },
  );
  expect(picker().getAllByRole("button")).toHaveLength(1);
  fireEvent.click(picker().getByRole("button", { name: "rev-a/refs.bib" }));
  expect(openCaptured).toHaveBeenLastCalledWith("rev-a/refs.bib");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("button", { name: "More actions" })).toHaveFocus();

  more();
  choose("Compare");
  fireEvent.click(
    screen.getByRole("button", { name: "Choose another version" }),
  );
  fireEvent.click(screen.getByRole("button", { name: /Draft B/ }));
  await screen.findByText("rev-b");
  more();
  choose("Open a captured file…");
  expect(picker().getByRole("heading", { name: "Reading" })).toBeVisible();
  expect(picker().getByRole("heading", { name: "Pinned" })).toBeVisible();
  fireEvent.click(picker().getByRole("button", { name: "rev-a/main.tex" }));
  expect(openCaptured).toHaveBeenLastCalledWith("rev-a/main.tex");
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
