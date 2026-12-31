import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import FileWorkspace from "./FileWorkspace";
import type { FileAdapter, FilePreview } from "../../lib/fileWorkspaceClient";

beforeEach(() => localStorage.clear());

const preview = (overrides: Partial<FilePreview>): FilePreview => ({
  path: "figures/plot.png",
  hash: "h",
  bytes: 2048,
  editable: false,
  truncated: false,
  externalPath: null,
  base64: null,
  mime: "image/png",
  text: null,
  ...overrides,
});
const open = (path: string, adapter: Partial<FileAdapter>) =>
  render(
    <FileWorkspace
      adapter={{ id: "pane-tools", read: vi.fn(), ...adapter }}
      paths={[]}
      initial={{ path }}
    />,
  );
const bars = (container: HTMLElement) =>
  container.querySelectorAll<HTMLElement>(".file-pane .ui-pane-toolbar");

it("shows an image’s controls and menu items in the pane’s one toolbar", async () => {
  const { container } = open("figures/plot.png", {
    read: async () => preview({ base64: "AA==" }),
  });
  const controls = await screen.findByRole("group", { name: "Image view" });
  expect(bars(container)).toHaveLength(1);
  const bar = bars(container)[0];
  expect(bar).toContainElement(controls);
  expect(bar).toHaveTextContent("figures");
  // The pane's ⋯ menu is the only one, and the viewer's items come first.
  const more = within(bar).getByRole("button", { name: "More actions" });
  expect(controls.compareDocumentPosition(more)).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
  fireEvent.click(more);
  const names = within(screen.getByRole("menu"))
    .getAllByRole("menuitem")
    .map((item) => item.dataset.label);
  expect(names.slice(0, 2)).toEqual(["Rotate clockwise", "Reload"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Rotate clockwise" }));
  expect(more).toHaveFocus();
  const image = screen.getByRole("img", { name: "figures/plot.png" });
  expect(image).toHaveStyle({ transform: "rotate(90deg)" });
  // Its items leave with it.
  act(() => void fireEvent.error(image));
  fireEvent.click(more);
  expect(screen.queryByRole("menuitem", { name: "Rotate clockwise" })).toBe(
    null,
  );
  expect(screen.getByRole("menuitem", { name: "Reload" })).toBeVisible();
});

it("keeps one toolbar for a data file and the rows inside it", async () => {
  const { container } = open("panel.dta", {
    read: async () => preview({ path: "panel.dta", mime: "", kind: "data" }),
    dictionary: async () => ({
      format: "stata",
      release: "118",
      rows: 2,
      rowsReadable: true,
      variableCount: 1,
      label: "Household survey",
      variables: [{ name: "wage", storageType: "double" }],
      valueLabels: [],
      notes: [],
    }),
    table: async () => ({
      columns: ["wage"],
      rows: [["1"], ["2"]],
      start: 0,
      pageSize: 100,
      totalRows: 2,
      sheet: null,
      sheets: [],
      preview: {
        nextOffset: null,
        endReached: true,
        columnCount: 1,
        clipped: [],
        approximate: false,
        stamp: "1",
      },
    }),
  });
  expect(
    await screen.findByRole("searchbox", {
      name: "Search names, labels and value labels",
    }),
  ).toBeVisible();
  expect(screen.getByText("Household survey")).toBeVisible();
  expect(bars(container)).toHaveLength(1);
  fireEvent.click(screen.getByRole("radio", { name: "Rows" }));
  expect(
    await screen.findByRole("button", { name: "Explore loaded rows" }),
  ).toBeVisible();
  expect(bars(container)).toHaveLength(1);
  expect(screen.queryByRole("searchbox")).toBeNull();
});

it("says once what a large file that is not UTF-8 leaves out", async () => {
  open("run.log", {
    read: async () =>
      preview({
        path: "run.log",
        mime: "text/plain",
        text: "first",
        truncated: true,
        approximateText: true,
        bytes: 5000,
        textBytes: 5,
      }),
  });
  expect(
    await screen.findByText(
      "Showing the first 5 bytes of 5 KB. Some characters may be wrong (not UTF-8). Read only.",
    ),
  ).toBeVisible();
});
